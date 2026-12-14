//! Handrolled signal bench (std only): median ns/set over 5 timed runs.
//! Run: cargo run -p lumen-core --example bench_signals --release

use lumen_core::{batch, signal, Computed, Effect};
use std::cell::Cell;
use std::hint::black_box;
use std::rc::Rc;
use std::time::Instant;

const WARMUP_SETS: u32 = 100_000;
const TIMED_SETS: u32 = 1_000_000;
const RUNS: usize = 5;
const BATCH_SIZE: u32 = 100;
const BATCHES_WARMUP: u32 = WARMUP_SETS / BATCH_SIZE;
const BATCHES_TIMED: u32 = TIMED_SETS / BATCH_SIZE;

fn median(mut samples: Vec<f64>) -> f64 {
    assert!(!samples.is_empty() && samples.len() % 2 == 1);
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[samples.len() / 2]
}

fn fmt_samples(samples: &[f64]) -> String {
    samples
        .iter()
        .map(|s| format!("{s:.3}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Scenario 1: one Signal<u32>, one Effect counting runs.
fn bench_single() {
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0usize));
    let last = Rc::new(Cell::new(0u32));
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        let last = last.clone();
        move || {
            let v = s.get();
            last.set(black_box(v));
            runs.set(runs.get() + 1);
        }
    });
    assert_eq!(runs.get(), 1, "single: initial effect run");

    for i in 1..=WARMUP_SETS {
        s.set(black_box(i));
    }
    assert_eq!(
        runs.get(),
        1 + WARMUP_SETS as usize,
        "single: warmup 1 run/set"
    );
    assert_eq!(last.get(), WARMUP_SETS, "single: warmup last value");

    let mut samples = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let base = WARMUP_SETS + run as u32 * TIMED_SETS;
        let runs_before = runs.get();
        let t = Instant::now();
        for i in 1..=TIMED_SETS {
            s.set(black_box(base + i));
        }
        let elapsed_ns = t.elapsed().as_nanos();
        assert_eq!(
            runs.get() - runs_before,
            TIMED_SETS as usize,
            "single: 1 run/set"
        );
        assert_eq!(last.get(), base + TIMED_SETS, "single: last value");
        let ns_per_set = elapsed_ns as f64 / TIMED_SETS as f64;
        println!(
            "  run {}: elapsed_ns={elapsed_ns} ns/set={ns_per_set:.3}",
            run + 1
        );
        samples.push(ns_per_set);
    }
    println!(
        "single: median_ns_per_set={:.3} (runs: {})",
        median(samples.clone()),
        fmt_samples(&samples)
    );
}

/// Scenario 2: 100 sets inside one batch() coalesce to exactly 1 effect run.
fn bench_batch() {
    let s = signal(0u32);
    let runs = Rc::new(Cell::new(0usize));
    let last = Rc::new(Cell::new(0u32));
    let _e = Effect::new({
        let s = s.clone();
        let runs = runs.clone();
        let last = last.clone();
        move || {
            let v = s.get();
            last.set(black_box(v));
            runs.set(runs.get() + 1);
        }
    });
    assert_eq!(runs.get(), 1, "batch: initial effect run");

    // Untimed invariant: 100 sets in one batch -> exactly 1 additional run.
    let runs_before = runs.get();
    batch(|| {
        for i in 1..=BATCH_SIZE {
            s.set(black_box(i));
        }
    });
    assert_eq!(runs.get() - runs_before, 1, "batch: 100 sets -> 1 run");
    assert_eq!(
        last.get(),
        BATCH_SIZE,
        "batch: last value after untimed batch"
    );

    // Warmup: BATCHES_WARMUP batches of BATCH_SIZE (= WARMUP_SETS sets).
    let runs_before = runs.get();
    for b in 0..BATCHES_WARMUP {
        let base = BATCH_SIZE + b * BATCH_SIZE;
        batch(|| {
            for i in 1..=BATCH_SIZE {
                s.set(black_box(base + i));
            }
        });
    }
    assert_eq!(
        runs.get() - runs_before,
        BATCHES_WARMUP as usize,
        "batch: warmup 1 run/batch"
    );
    assert_eq!(
        last.get(),
        BATCH_SIZE + WARMUP_SETS,
        "batch: warmup last value"
    );

    let mut samples = Vec::with_capacity(RUNS);
    let mut batch_samples = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let base0 = BATCH_SIZE + WARMUP_SETS + run as u32 * TIMED_SETS;
        let runs_before = runs.get();
        let t = Instant::now();
        for b in 0..BATCHES_TIMED {
            let base = base0 + b * BATCH_SIZE;
            batch(|| {
                for i in 1..=BATCH_SIZE {
                    s.set(black_box(base + i));
                }
            });
        }
        let elapsed_ns = t.elapsed().as_nanos();
        assert_eq!(
            runs.get() - runs_before,
            BATCHES_TIMED as usize,
            "batch: 1 run/batch"
        );
        assert_eq!(last.get(), base0 + TIMED_SETS, "batch: last value");
        let ns_per_set = elapsed_ns as f64 / TIMED_SETS as f64;
        let ns_per_batch = elapsed_ns as f64 / BATCHES_TIMED as f64;
        println!(
            "  run {}: elapsed_ns={elapsed_ns} ns/set={ns_per_set:.3} ns/batch={ns_per_batch:.3}",
            run + 1
        );
        samples.push(ns_per_set);
        batch_samples.push(ns_per_batch);
    }
    println!(
        "batch: median_ns_per_set={:.3} median_ns_per_batch={:.3} (ns/set runs: {})",
        median(samples.clone()),
        median(batch_samples),
        fmt_samples(&samples)
    );
}

/// Scenario 3: diamond A -> B (=2A) and C (=100A) Computeds -> Effect(B+C).
/// Per A set: B and C each recompute once, effect runs once, glitch-free.
fn bench_diamond() {
    let a = signal(0u32);
    let b_runs = Rc::new(Cell::new(0usize));
    let c_runs = Rc::new(Cell::new(0usize));
    let b = Computed::new({
        let a = a.clone();
        let b_runs = b_runs.clone();
        move || {
            b_runs.set(b_runs.get() + 1);
            a.get() * 2
        }
    });
    let c = Computed::new({
        let a = a.clone();
        let c_runs = c_runs.clone();
        move || {
            c_runs.set(c_runs.get() + 1);
            a.get() * 100
        }
    });
    let effect_runs = Rc::new(Cell::new(0usize));
    let last = Rc::new(Cell::new(0u32));
    let glitches = Rc::new(Cell::new(0usize));
    let _e = Effect::new({
        let effect_runs = effect_runs.clone();
        let last = last.clone();
        let glitches = glitches.clone();
        move || {
            let sum = b.get() + c.get();
            if sum % 102 != 0 {
                glitches.set(glitches.get() + 1);
            }
            last.set(black_box(sum));
            effect_runs.set(effect_runs.get() + 1);
        }
    });
    assert_eq!(effect_runs.get(), 1, "diamond: initial effect run");
    assert_eq!(last.get(), 0, "diamond: initial value");
    assert_eq!(glitches.get(), 0, "diamond: no initial glitch");

    let (e_before, b_before, c_before) = (effect_runs.get(), b_runs.get(), c_runs.get());
    for i in 1..=WARMUP_SETS {
        a.set(black_box(i));
    }
    assert_eq!(
        effect_runs.get() - e_before,
        WARMUP_SETS as usize,
        "diamond: warmup effect 1/set"
    );
    assert_eq!(
        b_runs.get() - b_before,
        WARMUP_SETS as usize,
        "diamond: warmup B 1/set"
    );
    assert_eq!(
        c_runs.get() - c_before,
        WARMUP_SETS as usize,
        "diamond: warmup C 1/set"
    );
    assert_eq!(last.get(), 102 * WARMUP_SETS, "diamond: warmup last value");
    assert_eq!(glitches.get(), 0, "diamond: warmup glitch-free");

    let mut samples = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let base = WARMUP_SETS + run as u32 * TIMED_SETS;
        let (e_before, b_before, c_before) = (effect_runs.get(), b_runs.get(), c_runs.get());
        let t = Instant::now();
        for i in 1..=TIMED_SETS {
            a.set(black_box(base + i));
        }
        let elapsed_ns = t.elapsed().as_nanos();
        assert_eq!(
            effect_runs.get() - e_before,
            TIMED_SETS as usize,
            "diamond: effect 1/set"
        );
        assert_eq!(
            b_runs.get() - b_before,
            TIMED_SETS as usize,
            "diamond: B 1/set"
        );
        assert_eq!(
            c_runs.get() - c_before,
            TIMED_SETS as usize,
            "diamond: C 1/set"
        );
        assert_eq!(last.get(), 102 * (base + TIMED_SETS), "diamond: last value");
        assert_eq!(glitches.get(), 0, "diamond: glitch-free");
        let ns_per_set = elapsed_ns as f64 / TIMED_SETS as f64;
        println!(
            "  run {}: elapsed_ns={elapsed_ns} ns/set={ns_per_set:.3}",
            run + 1
        );
        samples.push(ns_per_set);
    }
    println!(
        "diamond: median_ns_per_set={:.3} (runs: {})",
        median(samples.clone()),
        fmt_samples(&samples)
    );
}

fn main() {
    println!("bench_signals: warmup={WARMUP_SETS} sets, timed={TIMED_SETS} sets/run, runs={RUNS}");
    println!("== single: Signal<u32> -> Effect counter ==");
    bench_single();
    println!("== batch: {BATCH_SIZE} sets per batch ==");
    bench_batch();
    println!("== diamond: A -> B(2A) + C(100A) -> Effect ==");
    bench_diamond();
    println!("all invariants passed");
}
