//! Comprehensive benchmark suite (std only) with counting allocator.
//! Run: cargo run -p lumivy --example bench_all --release

use lumivy::router::Router;
use lumivy::{batch, el, fragment, render_to_string, signal, Computed, Effect, SsrData, View};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

struct CountingAlloc;

static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(new_size, Ordering::Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn reset_allocs() {
    ALLOC_COUNT.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
}

fn read_allocs() -> (usize, usize) {
    (
        ALLOC_COUNT.load(Ordering::Relaxed),
        ALLOC_BYTES.load(Ordering::Relaxed),
    )
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[samples.len() / 2]
}

const RUNS: usize = 5;

fn bench_signal_single() {
    const WARMUP: u32 = 100_000;
    const N: u32 = 1_000_000;
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0usize));
    let last = Rc::new(Cell::new(0u32));
    let _e = Effect::new({
        let runs = runs.clone();
        let last = last.clone();
        move || {
            last.set(black_box(s.get()));
            runs.set(runs.get() + 1);
        }
    });
    for i in 1..=WARMUP {
        s.set(black_box(i));
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base = WARMUP + r as u32 * N;
        let t = Instant::now();
        for i in 1..=N {
            s.set(black_box(base + i));
        }
        samples.push(t.elapsed().as_nanos() as f64 / N as f64);
    }
    assert_eq!(runs.get(), 1 + (WARMUP + RUNS as u32 * N) as usize);
    println!("signal_single: median={:.3} ns/set", median(samples));
}

fn bench_signal_batch_100() {
    const BATCH_SIZE: u32 = 100;
    const WARMUP_BATCHES: u32 = 1_000;
    const TIMED_BATCHES: u32 = 10_000;
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0usize));
    let last = Rc::new(Cell::new(0u32));
    let _e = Effect::new({
        let runs = runs.clone();
        let last = last.clone();
        move || {
            last.set(black_box(s.get()));
            runs.set(runs.get() + 1);
        }
    });
    for b in 0..WARMUP_BATCHES {
        let base = b * BATCH_SIZE;
        batch(|| {
            for i in 1..=BATCH_SIZE {
                s.set(black_box(base + i));
            }
        });
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base0 = (WARMUP_BATCHES + r as u32 * TIMED_BATCHES) * BATCH_SIZE;
        let t = Instant::now();
        for b in 0..TIMED_BATCHES {
            let base = base0 + b * BATCH_SIZE;
            batch(|| {
                for i in 1..=BATCH_SIZE {
                    s.set(black_box(base + i));
                }
            });
        }
        samples.push(t.elapsed().as_nanos() as f64 / (TIMED_BATCHES * BATCH_SIZE) as f64);
    }
    assert_eq!(
        runs.get(),
        1 + (WARMUP_BATCHES + RUNS as u32 * TIMED_BATCHES) as usize
    );
    println!("signal_batch_100: median={:.3} ns/set", median(samples));
}

fn bench_signal_diamond() {
    const WARMUP: u32 = 100_000;
    const N: u32 = 1_000_000;
    let a = signal(0u32);
    let b = Computed::new(move || a.get() * 2);
    let c = Computed::new(move || a.get() * 100);
    let runs = Rc::new(Cell::new(0usize));
    let last = Rc::new(Cell::new(0u32));
    let _e = Effect::new({
        let runs = runs.clone();
        let last = last.clone();
        move || {
            last.set(black_box(b.get() + c.get()));
            runs.set(runs.get() + 1);
        }
    });
    for i in 1..=WARMUP {
        a.set(black_box(i));
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base = WARMUP + r as u32 * N;
        let t = Instant::now();
        for i in 1..=N {
            a.set(black_box(base + i));
        }
        samples.push(t.elapsed().as_nanos() as f64 / N as f64);
    }
    assert_eq!(runs.get(), 1 + (WARMUP + RUNS as u32 * N) as usize);
    println!("signal_diamond: median={:.3} ns/set", median(samples));
}

fn bench_signal_large_batch_500() {
    const COUNT: usize = 500;
    const ITERS: usize = 1_000;
    let sigs: Vec<_> = (0..COUNT).map(|i| signal(i as u32)).collect();
    let runs = Rc::new(Cell::new(0usize));
    let _effects: Vec<_> = sigs
        .iter()
        .map(|s| {
            let s = *s;
            let runs = runs.clone();
            Effect::new(move || {
                black_box(s.get());
                runs.set(runs.get() + 1);
            })
        })
        .collect();
    for iter in 1..=100u32 {
        batch(|| {
            for (idx, s) in sigs.iter().enumerate() {
                s.set(black_box(iter.wrapping_add(idx as u32)));
            }
        });
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base = 1000u32 + (r * ITERS) as u32;
        let t = Instant::now();
        for iter in 0..ITERS {
            let v = base + iter as u32;
            batch(|| {
                for (idx, s) in sigs.iter().enumerate() {
                    s.set(black_box(v.wrapping_add(idx as u32)));
                }
            });
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "signal_large_batch_500: median={:.3} ns/batch ({:.3} us/batch)",
        median(samples.clone()),
        median(samples) / 1000.0
    );
}

fn bench_signal_disposed_1000() {
    const DISPOSED: usize = 1_000;
    const WARMUP: u32 = 10_000;
    const N: u32 = 200_000;
    let s = signal(0u32);
    for _ in 0..DISPOSED {
        let e = Effect::new({
            move || {
                black_box(s.get());
            }
        });
        drop(e);
    }
    let runs = Rc::new(Cell::new(0usize));
    let _live = Effect::new({
        let runs = runs.clone();
        move || {
            black_box(s.get());
            runs.set(runs.get() + 1);
        }
    });
    for i in 1..=WARMUP {
        s.set(black_box(i));
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base = WARMUP + r as u32 * N;
        let t = Instant::now();
        for i in 1..=N {
            s.set(black_box(base + i));
        }
        samples.push(t.elapsed().as_nanos() as f64 / N as f64);
    }
    assert_eq!(runs.get(), 1 + (WARMUP + RUNS as u32 * N) as usize);
    println!("signal_disposed_1000: median={:.3} ns/set", median(samples));
}

fn bench_signal_fanout_100() {
    const FANOUT: usize = 100;
    const WARMUP: u32 = 10_000;
    const N: u32 = 100_000;
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0usize));
    let _effects: Vec<_> = (0..FANOUT)
        .map(|_| {
            let runs = runs.clone();
            Effect::new(move || {
                black_box(s.get());
                runs.set(runs.get() + 1);
            })
        })
        .collect();
    for i in 1..=WARMUP {
        s.set(black_box(i));
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base = WARMUP + r as u32 * N;
        let t = Instant::now();
        for i in 1..=N {
            s.set(black_box(base + i));
        }
        samples.push(t.elapsed().as_nanos() as f64 / N as f64);
    }
    println!("signal_fanout_100: median={:.3} ns/set", median(samples));
}

fn bench_ssr_100_dynamic() {
    const ITERS: usize = 5_000;
    let sigs: Vec<_> = (0..100)
        .map(|i| signal(format!("dynamic-value-{i}-payload")))
        .collect();
    let tree: View = fragment(
        sigs.iter()
            .map(|s| el("p").child("prefix: ").child(*s).build()),
    );

    // Warmup
    for _ in 0..200 {
        let out = render_to_string(black_box(&tree));
        black_box(out);
    }

    reset_allocs();
    let out = render_to_string(black_box(&tree));
    let (allocs, bytes) = read_allocs();
    let out_len = out.len();
    drop(out);

    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            let html = render_to_string(black_box(&tree));
            black_box(html);
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "ssr_100_dynamic: median={:.3} ns/render | allocs={allocs} bytes={bytes} out_len={out_len}",
        median(samples)
    );
}

fn bench_router_miss_50() {
    const ITERS: usize = 50_000;
    let patterns: Vec<String> = (0..50)
        .map(|i| format!("/section-{i}/item/:id/detail"))
        .collect();
    let pat_refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&pat_refs, "/");
    let path = "/no/such/page/here";

    for _ in 0..1_000 {
        black_box(router.resolve(black_box(path)));
    }
    reset_allocs();
    let res = router.resolve(black_box(path));
    let (allocs, bytes) = read_allocs();
    assert!(res.is_none());

    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            black_box(router.resolve(black_box(path)));
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "router_miss_50: median={:.3} ns/resolve | allocs={allocs} bytes={bytes}",
        median(samples)
    );
}

fn bench_router_partial_miss_10() {
    const ITERS: usize = 50_000;
    let patterns: Vec<String> = (0..10)
        .map(|i| format!("/users/:id/posts/:post/comments-{i}"))
        .collect();
    let pat_refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&pat_refs, "/");
    let path = "/users/1/posts/2/likes";

    for _ in 0..1_000 {
        black_box(router.resolve(black_box(path)));
    }
    reset_allocs();
    let res = router.resolve(black_box(path));
    let (allocs, bytes) = read_allocs();
    assert!(res.is_none());

    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            black_box(router.resolve(black_box(path)));
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "router_partial_miss_10: median={:.3} ns/resolve | allocs={allocs} bytes={bytes}",
        median(samples)
    );
}

fn bench_signal_fanout_1000() {
    const FANOUT: usize = 1_000;
    const WARMUP: u32 = 1_000;
    const N: u32 = 10_000;
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0usize));
    let _effects: Vec<_> = (0..FANOUT)
        .map(|_| {
            let runs = runs.clone();
            Effect::new(move || {
                black_box(s.get());
                runs.set(runs.get() + 1);
            })
        })
        .collect();
    for i in 1..=WARMUP {
        s.set(black_box(i));
    }
    let mut samples = Vec::with_capacity(RUNS);
    for r in 0..RUNS {
        let base = WARMUP + r as u32 * N;
        let t = Instant::now();
        for i in 1..=N {
            s.set(black_box(base + i));
        }
        samples.push(t.elapsed().as_nanos() as f64 / N as f64);
    }
    println!("signal_fanout_1000: median={:.3} ns/set", median(samples));
}

fn bench_router_miss_500() {
    const ITERS: usize = 50_000;
    let patterns: Vec<String> = (0..500)
        .map(|i| format!("/section-{i}/item/:id/detail"))
        .collect();
    let pat_refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&pat_refs, "/");
    let path = "/no/such/page/here";

    for _ in 0..1_000 {
        black_box(router.resolve(black_box(path)));
    }
    reset_allocs();
    let res = router.resolve(black_box(path));
    let (allocs, bytes) = read_allocs();
    assert!(res.is_none());

    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            black_box(router.resolve(black_box(path)));
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "router_miss_500: median={:.3} ns/resolve | allocs={allocs} bytes={bytes}",
        median(samples)
    );
}

fn bench_router_hit_50() {
    const ITERS: usize = 50_000;
    let patterns: Vec<String> = (0..50)
        .map(|i| format!("/section-{i}/item/:id/detail"))
        .collect();
    let pat_refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let router = Router::with_path(&pat_refs, "/");
    let path = "/section-47/item/42/detail";

    for _ in 0..1_000 {
        black_box(router.resolve(black_box(path)));
    }
    assert!(router.resolve(path).is_some());

    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            black_box(router.resolve(black_box(path)));
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!("router_hit_50: median={:.3} ns/resolve", median(samples));

    reset_allocs();
    let matched = router.resolve_with(black_box(path), |pat, params| {
        (pat.len(), params[0].1.len())
    });
    let (allocs, bytes) = read_allocs();
    assert!(matched.is_some());
    let mut z_samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            black_box(router.resolve_with(black_box(path), |pat, params| {
                (pat.len(), params[0].1.len())
            }));
        }
        z_samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "router_hit_50_zero_alloc: median={:.3} ns/resolve | allocs={allocs} bytes={bytes}",
        median(z_samples)
    );
}

fn bench_ssr_data_json_100() {
    const ITERS: usize = 2_000;
    let data = SsrData::new();
    for i in 0..100 {
        data.insert(
            format!("item_{i:03}"),
            format!("value-{i}-payload-with-text-and-unicode-café"),
        );
    }
    let json = data.to_json();
    let mut samples = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let t = Instant::now();
        for _ in 0..ITERS {
            let parsed = SsrData::from_json(black_box(&json)).unwrap();
            let out = parsed.to_script_tag();
            black_box(out);
        }
        samples.push(t.elapsed().as_nanos() as f64 / ITERS as f64);
    }
    println!(
        "ssr_data_json_100: median={:.3} ns/roundtrip",
        median(samples)
    );
}

fn main() {
    println!("== lumivy bench_all ==");
    bench_signal_single();
    bench_signal_batch_100();
    bench_signal_diamond();
    bench_signal_large_batch_500();
    bench_signal_disposed_1000();
    bench_signal_fanout_100();
    bench_ssr_100_dynamic();
    bench_router_miss_50();
    bench_router_partial_miss_10();
    bench_signal_fanout_1000();
    bench_router_miss_500();
    bench_router_hit_50();
    bench_ssr_data_json_100();
}
